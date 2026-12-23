#![forbid(unsafe_code)]
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    fs::OpenOptions,
    io::Write,
    rc::{Rc, Weak},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
struct Product {
    serial: u32,
    key: u32,
    generation: u32,
    qty: Cell<i32>,
}
type Item = Rc<Product>;
struct Line {
    serial: u32,
    item: Item,
}
struct Order {
    serial: u32,
    line: Line,
}
struct Cart {
    serial: u32,
    item: Item,
}
struct Node {
    serial: u32,
    next: RefCell<Option<Weak<Node>>>,
}
fn node(serial: u32) -> Rc<Node> {
    Rc::new(Node {
        serial,
        next: RefCell::new(None),
    })
}
fn save(path: String, body: &str) {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    f.write_all(body.as_bytes()).unwrap();
    f.sync_all().unwrap();
}
fn main() {
    let start = Instant::now();
    let round = std::env::args().nth(1).unwrap().parse::<u32>().unwrap();
    assert!((1..=2).contains(&round));
    let live = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let token = format!("{live:x}");
    let mut rows = vec![format!("META|r={round}|session={token}")];
    let mut times = vec![];
    macro_rules! obs {($($arg:tt)*)=>{{rows.push(format!($($arg)*));times.push(start.elapsed().as_nanos() as u64);}}}
    let seq = Cell::new((live % 7000) as u32 + 20);
    let serial = || {
        let n = seq.get();
        seq.set(n + 1);
        n
    };
    let make = |key: u32, generation: u32, q: i32| {
        Rc::new(Product {
            serial: serial(),
            key,
            generation,
            qty: Cell::new(q),
        })
    };
    let q = if round == 1 { 17 } else { 23 };
    let (a, b) = if round == 1 {
        (make(61, 1, q), make(62, 1, q + 4))
    } else {
        let other = make(62, 1, q + 4);
        (make(61, 1, q), other)
    };
    let mut cart = Cart {
        serial: serial(),
        item: a.clone(),
    };
    let mut order = Order {
        serial: serial(),
        line: Line {
            serial: serial(),
            item: a.clone(),
        },
    };
    let mut p1_truth = Vec::new();
    for t in 0..3 {
        if t == 1 {
            cart.item.qty.set(q + 4);
            p1_truth.push("field");
        }
        if t == 2 {
            cart.item = b.clone();
            p1_truth.push("target");
        }
        let item = &cart.item;
        obs!(
            "P01|t={t}|root={}|item={}|gen={}|qty={}",
            cart.serial,
            item.serial,
            item.generation,
            item.qty.get()
        );
    }
    let mut p2_truth = Vec::new();
    for t in 0..3 {
        if t == 1 {
            order.line = Line {
                serial: serial(),
                item: a.clone(),
            };
            p2_truth.push("line");
        }
        if t == 2 {
            order.line.item = b.clone();
            p2_truth.push("item");
        }
        obs!(
            "P02|t={t}|root={}|line={}|item={}|qty={}",
            order.serial,
            order.line.serial,
            order.line.item.serial,
            order.line.item.qty.get()
        );
    }
    let flip = round == 2;
    let mut bindings = vec![];
    for lane in 0..2 {
        let product = make(77, 1, q);
        let shared = (lane == 0) != flip;
        let compare = if shared {
            product.clone()
        } else {
            make(77, 1, q)
        };
        let c = Cart {
            serial: serial(),
            item: compare,
        };
        let ord = Order {
            serial: serial(),
            line: Line {
                serial: serial(),
                item: product,
            },
        };
        let alias = Rc::ptr_eq(&ord.line.item, &c.item);
        bindings.push(if alias { "shared" } else { "independent" });
        for t in 0..3 {
            if t == 1 {
                ord.line.item.qty.set(q + 2);
                c.item.qty.set(q + 2);
            }
            if t == 2 {
                ord.line.item.qty.set(q + 8);
            }
            obs!(
                "P04|lane={lane}|t={t}|order={}|cart={}|x={}|y={}",
                ord.line.item.serial,
                c.item.serial,
                ord.line.item.qty.get(),
                c.item.qty.get()
            );
        }
    }
    let mut slots = vec![
        make(91, 1, q),
        make(92, 1, q),
        make(93, 1, q),
        make(94, 1, q),
    ];
    let prior = slots.iter().map(Rc::downgrade).collect::<Vec<_>>();
    for t in 0..2 {
        if t == 1 {
            slots.rotate_left(if flip { 3 } else { 1 });
            let k = slots.iter().position(|obj| obj.key == 92).unwrap();
            slots[k] = make(92, 2, q);
        }
        for (slot, o) in slots.iter().enumerate() {
            obs!(
                "P05|t={t}|slot={slot}|key={}|gen={}|item={}|qty={}",
                o.key,
                o.generation,
                o.serial,
                o.qty.get()
            );
        }
    }
    let retired = prior.iter().filter(|e| e.upgrade().is_none()).count();
    assert_eq!(retired, 1);
    // Control exposes only a reused business key and a slot, with no generation or token.
    for t in 0..2 {
        obs!("P05|t={t}|slot=4|key=95|qty={q}");
    }
    let products = if flip {
        vec![b.clone(), a.clone()]
    } else {
        vec![a.clone(), b.clone()]
    };
    for (slot, p) in products.iter().enumerate() {
        obs!(
            "P03|slot={slot}|key={}|item={}|qty={}",
            p.key,
            p.serial,
            p.qty.get()
        );
    }
    obs!(
        "P03|root={}|line={}|item={}|cart={}",
        order.serial,
        order.line.serial,
        order.line.item.serial,
        cart.item.serial
    );
    let mut list = [61u16, 62u16];
    for t in 0..3 {
        if t == 1 {
            list.swap(0, 1);
        }
        let rev = if t < 2 { 1 } else { 2 };
        let coupon = if t == 0 { "4" } else { "none" };
        obs!(
            "P06|t={t}|layout={rev}|item={}|qty={}|ids={},{}|coupon={coupon}",
            if t == 0 { a.serial } else { b.serial },
            if t == 0 { q } else { q + 1 },
            list[0],
            list[1]
        );
    }
    obs!("P06|t=3|layout=19|raw=0042");
    let blank = node(serial());
    let dead = node(serial());
    let source = node(serial());
    let hole = node(serial());
    let omitted = node(serial());
    let left = node(serial());
    let right = node(serial());
    for (x, y) in [
        (&source, &dead),
        (&hole, &omitted),
        (&left, &right),
        (&right, &left),
    ] {
        *x.next.borrow_mut() = Some(Rc::downgrade(y));
    }
    drop(dead);
    let mut p7_truth = Vec::new();
    let mut heads = vec![
        (&blank, "null"),
        (&source, "released"),
        (&hole, "missing"),
        (&left, "cycle"),
    ];
    if flip {
        heads.rotate_left(2);
    }
    for (lane, (root, truth)) in heads.iter().enumerate() {
        p7_truth.push(*truth);
        obs!("P07|lane={lane}|root={}", root.serial);
    }
    for n in [&blank, &source, &hole, &left, &right] {
        let target = match n.next.borrow().as_ref() {
            None => "null".to_string(),
            Some(w) => w
                .upgrade()
                .map(|to| to.serial.to_string())
                .unwrap_or("expired".to_string()),
        };
        obs!("P07|node={}|next={target}", n.serial);
    }
    obs!(
        "P08|path=order.line.item.qty|layout=1|type=i32|key={}|gen={}|item={}|v={}",
        order.line.item.key,
        order.line.item.generation,
        order.line.item.serial,
        order.line.item.qty.get()
    );
    for line in &rows {
        assert!(
            line.len() <= 100
                && line
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || " _.|=,/+-".contains(c))
        );
    }
    assert!(rows.len() <= 128);
    let evidence = rows.join("\n") + "\n";
    let name = format!("round-{round}.txt");
    save(name.clone(), &evidence);
    let truth = json!({"round":round,"session":token,"pid":std::process::id(),"monotonicNs":times,
 "allocationOrder":if flip{vec![62,61]}else{vec![61,62]},
 "expect":{"P01":p1_truth,"P02":p2_truth,"P03":order.line.item.key,"P04":bindings,
 "P05":{"retained":prior.len()-retired,"replaced":retired,"uncertain":1,"releasedKey":92},
 "P06":{"fields":["item","details.qty","ids.0","ids.1","coupon"],"unknown":19},
 "P07":p7_truth,"P08":{"path":"order.line.item.qty","value":order.line.item.qty.get()}}});
    save(
        format!("truth-{round}.json"),
        &serde_json::to_string_pretty(&truth).unwrap(),
    );
    println!("{name} {} rows, session {token}", rows.len());
}
