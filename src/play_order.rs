use rand::seq::SliceRandom;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RandomOrder {
    bag: Vec<usize>,
    past: Vec<usize>,
    future: Vec<usize>,
    last: Option<usize>,
    size: usize,
}
impl RandomOrder {
    pub fn step(&mut self, current: Option<usize>, len: usize, previous: bool) -> Option<usize> {
        if len == 0 {
            return None;
        }
        let current = current.filter(|&i| i < len);
        if len > self.size && self.last == current {
            self.bag.extend(self.size..len);
            self.bag.shuffle(&mut rand::rng());
            self.size = len;
        }
        if self.size != len || self.last != current {
            *self = Self {
                size: len,
                last: current,
                ..Default::default()
            };
        }
        let next = if previous {
            if let Some(i) = self.past.pop() {
                if let Some(c) = current {
                    self.future.push(c);
                }
                i
            } else {
                return current;
            }
        } else {
            let next = if let Some(i) = self.future.pop() {
                i
            } else {
                if self.bag.is_empty() {
                    self.bag = (0..len).filter(|i| Some(*i) != current).collect();
                    self.bag.shuffle(&mut rand::rng());
                }
                self.bag.pop().or(current).unwrap_or(0)
            };
            if let Some(c) = current {
                if self.past.len() >= 256 {
                    self.past.remove(0);
                }
                self.past.push(c);
            }
            next
        };
        self.last = Some(next);
        Some(next)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn appended_tracks_join_the_remaining_shuffle_without_replaying_visited_songs() {
        let mut s = RandomOrder::default();
        let mut current = 0;
        let mut visited = std::collections::HashSet::from([0]);
        for _ in 0..4 {
            current = s.step(Some(current), 10, false).unwrap();
            assert!(visited.insert(current));
        }
        for _ in 0..10 {
            current = s.step(Some(current), 15, false).unwrap();
            assert!(visited.insert(current));
        }
        assert_eq!(visited.len(), 15);
    }
    #[test]
    fn shuffle_visits_all_before_repeat_and_backtracks() {
        let mut s = RandomOrder::default();
        let mut current = 0;
        let mut visited = std::collections::HashSet::from([0]);
        let mut path = vec![0];
        for _ in 0..19 {
            current = s.step(Some(current), 20, false).unwrap();
            assert!(visited.insert(current));
            path.push(current);
        }
        let prev = s.step(Some(current), 20, true).unwrap();
        assert_eq!(prev, path[18]);
        assert_eq!(s.step(Some(prev), 20, false), Some(current));
    }
    #[test]
    fn empty_single_and_resized_queue() {
        let mut s = RandomOrder::default();
        assert_eq!(s.step(None, 0, false), None);
        assert_eq!(s.step(Some(0), 1, false), Some(0));
        for _ in 0..20 {
            let n = s.step(Some(0), 2, false).unwrap();
            assert_eq!(n, 1);
        }
        assert!(s.step(Some(0), 50, false).unwrap() < 50);
    }
}
