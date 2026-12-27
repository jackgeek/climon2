//! A web view as the notifications see it: whether it can be seen and has the
//! focus, what it did with its toast, and the requests of its page.
use super::view::{Page, settled};
use climon2_test_term::browser_pairing::Browser;
use serde_json::{Value, json};

const SIZE: (u16, u16) = (80, 24);

/// The report of a page that cannot be seen, beside what it always says.
pub fn hidden() -> Value {
    json!({ "visible": false, "focused": false })
}

/// A web view and the number of its last request.
pub struct View {
    pub page: Page,
    pub ids: u64,
}

impl View {
    /// A web view of `browser` that reports itself as usual but for `but`,
    /// once the web monitor's library knows it.
    pub fn open(browser: &Browser, but: &Value) -> Self {
        let mut page = Page::open(browser, SIZE.0, SIZE.1);
        page.presents(SIZE.0, SIZE.1, but);
        let mut view = Self { page, ids: 0 };
        view.settles();
        view
    }

    pub fn settles(&mut self) {
        settled(&mut self.page, &mut self.ids);
    }

    pub fn presents(&mut self, but: &Value) {
        self.page.presents(SIZE.0, SIZE.1, but);
        self.settles();
    }

    /// Makes the request that `request` gives for its number.
    pub fn asks(&mut self, request: impl FnOnce(u64) -> Value) {
        self.ids += 1;
        let request = request(self.ids);
        self.page.view.say(&request.to_string());
        assert_eq!(self.page.result(self.ids), Value::Null);
    }

    /// The session reference of the session that shows `title`, once its
    /// state is `state`. What the web monitor made of that change for
    /// notifications is made by then.
    pub fn sees(&mut self, title: &str, state: &str) -> String {
        let row = |page: &Page| {
            let mut rows = page.listed.iter();
            let found = rows.find(|(_, row)| row["title"] == title && row["state"] == state);
            found.map(|(session, _)| session.clone())
        };
        self.page.until(title, |page| row(page).is_some());
        row(&self.page).unwrap()
    }

    /// Dismisses the toast of `kind` that says `title`, once it shows.
    pub fn dismisses(&mut self, title: &str, kind: &str) {
        self.page.until("the toast", |page| {
            page.toast["text"] == title && page.toast["kind"] == kind
        });
        self.page.answers_toast("toast_dismissed");
        self.settles();
    }
}
