//! Boxes a host shows, found by the title set into their top border: the
//! links dialog's rounded box and the square confirmations over it, as the
//! packaged suites and `climon2-measure` (#946) read them. Screen text has
//! one character per host column.

/// The links dialog's title, set into its rounded top border.
pub const LINKS: &str = " links ";

/// The lines inside the box on `screen` whose top border starts with
/// `title`, without its borders or the spaces that pad them; none while it
/// is not drawn whole. The links dialog's border is rounded, the forget
/// confirmation's square.
pub fn boxed(screen: &str, title: &str) -> Option<Vec<String>> {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    let rounded = title == LINKS;
    let top = format!("{}{title}", ["┌", "╭─"][usize::from(rounded)]);
    let [corner, bottom] = [['┐', '└'], ['╮', '╰']][usize::from(rounded)];
    let (row, left) = screen.lines().enumerate().find_map(|(row, line)| {
        let at = line.find(&top)?;
        Some((row, line[..at].chars().count()))
    })?;
    let right = (left + 1..lines[row].len()).find(|column| lines[row][*column] == corner)?;
    let mut inside = Vec::new();
    for line in &lines[row + 1..] {
        match line.get(left) {
            Some(each) if *each == bottom => return Some(inside),
            Some('│') if line.get(right) == Some(&'│') => {
                let text: String = line[left + 1..right].iter().collect();
                inside.push(text.trim().to_owned());
            }
            _ => return None,
        }
    }
    None
}
