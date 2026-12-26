use khora_core::merge::Tolerated;

fn field_of<T: Tolerated>() {}

fn main() {
    field_of::<u32>();
}
