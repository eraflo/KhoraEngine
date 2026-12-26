use khora_core::merge::MergeNumber;

fn field_of<T: MergeNumber>() {}

fn main() {
    field_of::<String>();
}
