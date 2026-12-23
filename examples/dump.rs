//! Prints the UUIDs of every list in order, to compare against the app.

use things_rs::model::{self, Item, Snapshot};

fn main() {
    let path = model::database_path().expect("no Things database");
    let snapshot = Snapshot::load(&model::open(&path).unwrap()).unwrap();
    let print = |name: &str, items: Vec<Item>| {
        let uuids: Vec<String> = items.into_iter().map(|i| i.uuid).collect();
        println!("{name}\t{}", uuids.join(","));
    };
    print("inbox", snapshot.inbox());
    print("today", snapshot.today());
    print("upcoming", snapshot.upcoming());
    print("anytime", snapshot.anytime());
    print("someday", snapshot.someday());
    print("logbook", snapshot.logbook());
    print("trash", snapshot.trash());
    print("projects", snapshot.projects().cloned().collect());
    for project in snapshot.projects() {
        let name = format!("project:{}", project.uuid);
        print(&name, snapshot.project_todos(&project.uuid));
    }
    for area in &snapshot.areas {
        print(
            &format!("area:{}", area.uuid),
            snapshot.area_items(&area.uuid),
        );
    }
}
