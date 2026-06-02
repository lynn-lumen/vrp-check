pub struct FilterWith<I, P, S> {
    iterator: I,
    predicate: P,
    state: S,
}

impl<I: Iterator, S, P: FnMut(&I::Item, &mut S) -> bool> Iterator for FilterWith<I, P, S> {
    type Item = I::Item;

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let (_, upper) = self.iterator.size_hint();
        (0, upper)
    }

    fn next(&mut self) -> Option<I::Item> {
        self.iterator
            .find(|item| (self.predicate)(item, &mut self.state))
    }
}

pub trait Filter: Iterator + Sized {
    fn filter_with<S, P: FnMut(&Self::Item, &mut S) -> bool>(
        self,
        initial_state: S,
        predicate: P,
    ) -> FilterWith<Self, P, S> {
        FilterWith {
            iterator: self,
            state: initial_state,
            predicate,
        }
    }
}
impl<T: Iterator> Filter for T {}
