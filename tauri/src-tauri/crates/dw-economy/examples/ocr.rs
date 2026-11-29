//! Reads a FinancialJuice "<bank> Interest Rate Probabilities" picture as the app does (Apple Vision OCR, then the
//! validated table): `cargo run -p dw-economy --example ocr -- <picture.png> <BANK>`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (Some(path), Some(bank)) = (a.get(1), a.get(2)) else {
        eprintln!("usage: ocr <picture> <bank>");
        std::process::exit(2)
    };
    let bytes = std::fs::read(path).expect("picture");
    let lines = dw_economy::ocr::recognize(&bytes);
    for l in &lines {
        println!("{:>6.3} {:>6.3} {:>6.3} {:>6.3}  {}", l.x, l.y, l.w, l.h, l.text);
    }
    let t = dw_economy::ratetables::read_picture(&lines, bank, f64::NAN);
    println!("fault {:?} effective {}", t.fault, t.effective);
    for r in &t.rows {
        println!("{}  implied {:.3}  move {:.1}  total {:.1}", r.month, r.implied, r.mv, r.total);
    }
}
