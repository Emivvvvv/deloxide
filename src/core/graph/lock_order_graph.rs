//! Lock Order Graph for detecting lock ordering violations
//!
//! This module implements a lock order graph that tracks the order in which locks
//! are acquired across all threads. It detects potential deadlocks by identifying
//! lock ordering violations, even when threads don't actually block.
//!
//! # How it works
//!
//! When a thread holds lock A and then acquires lock B, we record that A < B.
//! If later we see an attempt to acquire A while holding B (B < A), this creates
//! a cycle in the lock order and indicates a potential deadlock.

use crate::core::types::LockId;
use fxhash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

/// Maximum number of cached cycle detection results
const MAX_CYCLE_CACHE_ENTRIES: usize = 1000;

/// How a lock is held or requested
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LockMode {
    /// Read access to an RwLock
    Shared,
    /// Mutex or write access to an RwLock
    Exclusive,
}

impl LockMode {
    /// Two readers don't block each other, everything else does
    fn conflicts_with(self, other: LockMode) -> bool {
        self == LockMode::Exclusive || other == LockMode::Exclusive
    }
}

/// Cache entry for cycle detection results
#[derive(Debug, Clone)]
struct CacheEntry {
    /// Generation when this entry was created
    generation: u64,
    /// The cycle found, or None if no cycle
    result: Option<Vec<LockId>>,
}

/// Represents a directed edge in the lock order graph
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LockOrderEdge {
    /// Lock that must be acquired before `after`
    pub before: LockId,
    /// How `before` was held
    pub before_mode: LockMode,
    /// Lock that must be acquired after `before`
    pub after: LockId,
    /// How `after` was requested
    pub after_mode: LockMode,
}

/// Lock order graph that tracks lock acquisition ordering
///
/// The graph maintains edges representing the order in which locks are acquired.
/// An edge from lock A to lock B means that A has been acquired before B in some
/// execution path.
#[derive(Debug)]
pub struct LockOrderGraph {
    /// Adjacency list: maps each lock to the edges that start from it
    edges: FxHashMap<LockId, FxHashSet<LockOrderEdge>>,

    /// Reverse adjacency list: maps each lock to the set of locks that come before it
    /// Used for cleanup when a lock is destroyed
    reverse_edges: FxHashMap<LockId, FxHashSet<LockId>>,

    /// Optimization 2: Cache for cycle detection results
    /// Key: queried edge, Value: cached result with generation
    cycle_cache: FxHashMap<LockOrderEdge, CacheEntry>,

    /// Generation counter, incremented on each edge addition and lock removal
    /// Used to invalidate stale cache entries
    generation: u64,

    // Cached buffers for BFS to avoid repeated allocations
    // A lock can be reached in both modes, so nodes are (lock, requested mode) pairs
    bfs_queue: VecDeque<(LockId, LockMode)>,
    bfs_visited: FxHashSet<(LockId, LockMode)>,
    bfs_parent: FxHashMap<(LockId, LockMode), (LockId, LockMode)>,
}

impl LockOrderGraph {
    /// Create a new empty lock order graph
    pub fn new() -> Self {
        LockOrderGraph {
            edges: FxHashMap::default(),
            reverse_edges: FxHashMap::default(),
            cycle_cache: FxHashMap::default(),
            generation: 0,
            bfs_queue: VecDeque::with_capacity(64),
            bfs_visited: FxHashSet::default(),
            bfs_parent: FxHashMap::default(),
        }
    }

    /// Add an edge to the lock order graph indicating that `before` must be acquired before `after`
    ///
    /// # Arguments
    /// * `edge` - Locks in the order they were acquired and how they were used
    ///
    /// # Returns
    /// `Some(Vec<LockId>)` containing a cycle if adding this edge creates a lock order violation,
    /// `None` if the edge is valid and doesn't create a cycle
    pub fn add_edge(&mut self, edge: LockOrderEdge) -> Option<Vec<LockId>> {
        // Don't add self-edges
        if edge.before == edge.after {
            return None;
        }

        // Optimization 2: Check cache first
        if let Some(cached) = self.cycle_cache.get(&edge) {
            // Cache hit! Check if still valid (same generation means the graph is the same)
            if cached.generation == self.generation {
                return cached.result.clone();
            }
        }

        // Check if adding this edge would create a cycle (i.e., if there's already a path from `after` to `before`)
        let cycle_result = self.find_path(&edge).map(|mut cycle| {
            // Found a cycle: there's already a path after -> ... -> before
            // Adding before -> after would complete the cycle
            cycle.push(edge.after); // Close the cycle
            cycle
        });

        // If no cycle, record the edge
        if cycle_result.is_none() && self.edges.entry(edge.before).or_default().insert(edge) {
            self.reverse_edges
                .entry(edge.after)
                .or_default()
                .insert(edge.before);

            // Increment generation to invalidate cache entries
            // (they're based on the old graph state)
            self.generation = self.generation.wrapping_add(1);
        }

        // Clear cache if it gets too large
        if self.cycle_cache.len() >= MAX_CYCLE_CACHE_ENTRIES {
            self.cycle_cache.clear();
        }
        self.cycle_cache.insert(
            edge,
            CacheEntry {
                generation: self.generation,
                result: cycle_result.clone(),
            },
        );

        cycle_result
    }

    /// Find a path from `edge.after` to `edge.before` in the lock order graph using BFS
    ///
    /// Threads can only block each other on a lock if one of them needs it exclusively.
    /// So the path continues from a lock only if its next holder conflicts with the request.
    ///
    /// # Arguments
    /// * `edge` - The edge that would close the cycle
    ///
    /// # Returns
    /// `Some(Vec<LockId>)` containing the path from `after` to `before` if one exists,
    /// `None` if no path exists
    fn find_path(&mut self, edge: &LockOrderEdge) -> Option<Vec<LockId>> {
        // Optimization 3a: Early termination - check if there are any edges from start
        if !self.edges.contains_key(&edge.after) {
            return None;
        }

        // Standard BFS with early termination, reusing cached buffers
        self.bfs_queue.clear();
        self.bfs_visited.clear();
        self.bfs_parent.clear();

        let start = (edge.after, edge.after_mode);
        self.bfs_queue.push_back(start);
        self.bfs_visited.insert(start);

        while let Some(current) = self.bfs_queue.pop_front() {
            let (lock_id, requested_mode) = current;
            for next in self.edges.get(&lock_id).into_iter().flatten() {
                let neighbor = (next.after, next.after_mode);
                if !requested_mode.conflicts_with(next.before_mode)
                    || !self.bfs_visited.insert(neighbor)
                {
                    continue;
                }
                self.bfs_parent.insert(neighbor, current);

                // Optimization 3b: Early termination - found the target
                if next.after == edge.before && next.after_mode.conflicts_with(edge.before_mode) {
                    // Reconstruct path immediately
                    let mut path = vec![next.after];
                    let mut node = neighbor;
                    while let Some(&prev) = self.bfs_parent.get(&node) {
                        path.push(prev.0);
                        node = prev;
                    }
                    path.reverse();
                    return Some(path);
                }

                self.bfs_queue.push_back(neighbor);
            }
        }

        None
    }

    /// Remove all edges involving a specific lock
    ///
    /// This is called when a lock is destroyed.
    ///
    /// # Arguments
    /// * `lock_id` - ID of the lock to remove
    pub fn remove_lock(&mut self, lock_id: LockId) {
        let outgoing = self.edges.remove(&lock_id);
        let incoming = self.reverse_edges.remove(&lock_id);
        if outgoing.is_none() && incoming.is_none() {
            return;
        }

        // Remove outgoing edges
        for edge in outgoing.into_iter().flatten() {
            if let Some(preds) = self.reverse_edges.get_mut(&edge.after) {
                preds.remove(&lock_id);
                if preds.is_empty() {
                    self.reverse_edges.remove(&edge.after);
                }
            }
        }

        // Remove incoming edges
        for predecessor in incoming.into_iter().flatten() {
            if let Some(succs) = self.edges.get_mut(&predecessor) {
                succs.retain(|edge| edge.after != lock_id);
                if succs.is_empty() {
                    self.edges.remove(&predecessor);
                }
            }
        }

        // Cached cycles may go through the removed lock
        self.generation = self.generation.wrapping_add(1);
        self.cycle_cache.clear();
    }
}

impl Default for LockOrderGraph {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LockMode::{Exclusive, Shared};

    fn edge(
        before: LockId,
        before_mode: LockMode,
        after: LockId,
        after_mode: LockMode,
    ) -> LockOrderEdge {
        LockOrderEdge {
            before,
            before_mode,
            after,
            after_mode,
        }
    }

    fn exclusive(before: LockId, after: LockId) -> LockOrderEdge {
        edge(before, Exclusive, after, Exclusive)
    }

    #[test]
    fn test_simple_cycle_detection() {
        let mut graph = LockOrderGraph::new();

        // Create A -> B -> A cycle
        assert!(graph.add_edge(exclusive(1, 2)).is_none()); // A -> B, no cycle yet

        // This should detect cycle: A -> B, then B -> A completes cycle
        if let Some(cycle) = graph.add_edge(exclusive(2, 1)) {
            assert!(cycle.len() >= 2); // Should have at least the cycle nodes
            assert!(cycle.contains(&1)); // Should contain lock 1
            assert!(cycle.contains(&2)); // Should contain lock 2
        } else {
            panic!("Should have detected cycle");
        }
    }

    #[test]
    fn test_direct_cycle() {
        let mut graph = LockOrderGraph::new();

        // Direct cycle: 1 -> 2, then 2 -> 1
        assert!(graph.add_edge(exclusive(1, 2)).is_none());
        assert!(graph.add_edge(exclusive(2, 1)).is_some());
    }

    #[test]
    fn test_no_false_cycles() {
        let mut graph = LockOrderGraph::new();

        // Linear chain: A -> B -> C (no cycle)
        assert!(graph.add_edge(exclusive(1, 2)).is_none());
        assert!(graph.add_edge(exclusive(2, 3)).is_none());
        assert!(graph.add_edge(exclusive(1, 3)).is_none()); // Redundant but valid
    }

    #[test]
    fn test_cache_behavior() {
        let mut graph = LockOrderGraph::new();

        // First check should miss cache and do BFS
        assert!(graph.add_edge(exclusive(1, 2)).is_none());

        // Same check should hit cache
        assert!(graph.add_edge(exclusive(1, 2)).is_none());

        // Adding new edge should invalidate cache
        assert!(graph.add_edge(exclusive(3, 4)).is_none());

        // Cache should work for new queries
        assert!(graph.add_edge(exclusive(3, 4)).is_none());
    }

    #[test]
    fn removed_lock_invalidates_cached_cycle() {
        let mut graph = LockOrderGraph::new();
        assert!(graph.add_edge(exclusive(1, 2)).is_none());
        assert!(graph.add_edge(exclusive(2, 3)).is_none());
        assert!(graph.add_edge(exclusive(3, 1)).is_some());

        graph.remove_lock(2);

        assert!(graph.add_edge(exclusive(3, 1)).is_none());
    }

    #[test]
    fn cycle_cache_stays_bounded_with_rejected_edges() {
        let mut graph = LockOrderGraph::new();
        for lock in 1..60 {
            assert!(graph.add_edge(exclusive(lock, lock + 1)).is_none());
        }
        for before in 2..=60 {
            for after in 1..before {
                assert!(graph.add_edge(exclusive(before, after)).is_some());
                assert!(graph.cycle_cache.len() <= MAX_CYCLE_CACHE_ENTRIES);
            }
        }

        for lock in 1..=60 {
            graph.remove_lock(lock);
        }
        assert!(graph.edges.is_empty());
        assert!(graph.reverse_edges.is_empty());
        assert!(graph.cycle_cache.is_empty());
    }

    #[test]
    fn readers_do_not_conflict_with_each_other() {
        let mut graph = LockOrderGraph::new();
        assert!(graph.add_edge(edge(1, Shared, 2, Exclusive)).is_none());

        // Both threads only read lock 1
        assert!(graph.add_edge(edge(2, Exclusive, 1, Shared)).is_none());
        // This one needs it exclusively
        assert!(graph.add_edge(edge(2, Exclusive, 1, Exclusive)).is_some());

        // Reader is blocked by a thread that holds the lock exclusively
        assert!(graph.add_edge(edge(3, Exclusive, 4, Exclusive)).is_none());
        assert!(graph.add_edge(edge(4, Exclusive, 3, Shared)).is_some());
    }
}
