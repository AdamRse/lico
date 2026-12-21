//! `FakeHttp`: canned answers per URL for this crate's tests (unknown URLs get a 404).

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::http::{Header, Http, HttpError, Response};

#[derive(Default)]
pub struct FakeHttp {
    answers: Mutex<BTreeMap<String, Response>>,
    calls: Mutex<Vec<String>>,
}

impl FakeHttp {
    pub fn answer(&self, url: &str, status: u16, body: Vec<u8>) {
        self.answers
            .lock()
            .unwrap()
            .insert(url.to_owned(), Response { status, body });
    }

    pub fn json(&self, url: &str, body: &str) {
        self.answer(url, 200, body.as_bytes().to_vec());
    }

    /// Requested URLs (POST bodies appended after a space).
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn reply(&self, url: &str, call: String) -> Result<Response, HttpError> {
        self.calls.lock().unwrap().push(call);
        Ok(self
            .answers
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .unwrap_or(Response {
                status: 404,
                body: Vec::new(),
            }))
    }
}

impl Http for FakeHttp {
    fn get(&self, url: &str, _: &[Header]) -> Result<Response, HttpError> {
        self.reply(url, url.to_owned())
    }

    fn post(&self, url: &str, _: &[Header], body: &str) -> Result<Response, HttpError> {
        self.reply(url, format!("{url} {body}"))
    }
}
