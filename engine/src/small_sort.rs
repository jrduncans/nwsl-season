//! A sort for short lists, such as a league's teams or a visitor's choices.
//!
//! The standard sorts are fast for long lists, but the compiler makes another copy of
//! them for every kind of list, at about 4 KB of WebAssembly each. This is an insertion
//! sort, which is a few instructions, and as quick for a few dozen items. Its time grows
//! with the square of the length, so a list without a small limit needs a standard one.

use std::cmp::Ordering;

pub trait SmallSort<T> {
    /// Sorts a short list. Equal items stay in order.
    fn small_sort_by(&mut self, compare: impl FnMut(&T, &T) -> Ordering);
}

impl<T> SmallSort<T> for [T] {
    fn small_sort_by(&mut self, mut compare: impl FnMut(&T, &T) -> Ordering) {
        for end in 1..self.len() {
            let mut at = end;
            while at > 0 && compare(&self[at - 1], &self[at]).is_gt() {
                self.swap(at - 1, at);
                at -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_sorts_as_the_standard_stable_sort_does() {
        for length in 0..40_usize {
            // Few keys, so many are equal, and the second number tells those apart.
            let list: Vec<_> = (0..length).map(|at| (at * 7 % 5, at)).collect();
            let (mut small, mut standard) = (list.clone(), list);
            small.small_sort_by(|a, b| a.0.cmp(&b.0));
            standard.sort_by_key(|item| item.0);
            assert_eq!(small, standard);
        }
    }
}
