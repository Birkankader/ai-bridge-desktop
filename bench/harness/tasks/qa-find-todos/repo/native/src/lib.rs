/// Join the items with commas.
pub fn join(items: &[&str]) -> String {
    // TODO: avoid the allocation for a single item
    items.join(",")
}

pub fn count_todo(items: &[&str]) -> usize {
    items.iter().filter(|item| item.starts_with("todo:")).count()
}
