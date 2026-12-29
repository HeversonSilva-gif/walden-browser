use super::{Id, Model, ffi};
pub use ffi::{walden_Candidate as Candidate, walden_SleepReview as Review};

impl Model {
    pub fn stop_scan(&mut self) {
        self.batch = Default::default();
        self.candidates.clear();
    }

    pub fn review(&self, id: Id) -> Option<&Review> {
        self.reviews
            .binary_search_by_key(&id, |row| row.id)
            .ok()
            .map(|i| &self.reviews[i])
    }
}
