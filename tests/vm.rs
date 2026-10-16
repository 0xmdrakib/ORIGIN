use origin_lang::{
    compile,
    host_io::IoHost,
    ir::{CheckedIr, VmLimits},
    project,
};
use serde_json::Value;
fn metrics(mut value: Value) -> Value {
    value.as_object_mut().unwrap().remove("elapsed_ns");
    value
}
fn pair(source: &str) -> CheckedIr {
    let c = compile(source).unwrap();
    let ir = c.lower_ir().unwrap();
    let ast = c.run_measured();
    let vm = ir.run_measured_with_io(&mut IoHost::default(), VmLimits::default());
    assert_eq!(ast.result, vm.result.map_err(|e| e.diagnostic), "{source}");
    assert_eq!(
        metrics(serde_json::to_value(ast.metrics).unwrap()),
        metrics(serde_json::to_value(vm.metrics).unwrap()),
        "{source}"
    );
    assert!(vm.vm.peak_slots <= vm.vm.live_slot_limit);
    ir
}
#[test]
fn direct_control_data_and_error_cases_match_reference_metering() {
    for source in [
        "record Row{items:List<Int>}var r=Row(items:[1,2]);r.items[1]=8;print(r.items[1]);print(len(r.items));",
        "let values=[[1,2],[3,4]];print(values[1][0]);print(len(values[0]));print(\"বাংলা🧪\"[2]);",
        "var n=0;while n<5{let x=n;n=n+1;if x==2{continue;}if x==4{break;}print(x);}",
        "enum E<T>{A{x:T},B}fn run<T>(e:E<T>)->T{match e{E::A{x:v}=>{return v;}E::B=>{return run(E::A(x:run(e)));}}}print(run(E::A(x:7)));",
        "var x=2;let f=fn [x](n:Int)->Int{return x+n;};x=9;let g=fn [f](n:Int)->Int{return f(n)*2;};print(g(3));",
        "fn plus(x:Int)->Int{return x+1;}let fs=[fn plus,fn plus];let f=fs[1];print(f(4));",
        "fn f(n:Int)->Int{if n<0{return 0;}else if n==0{return 1;}else{return f(n-1)+n;}}print(f(4));",
        "print(true || 1/0==0);print(false && 1/0==0);",
        "var a=[[1,2]];a[0][9]=3;",
        "print((-9223372036854775807-1)/-1);",
        "while true{}",
        "fn loop(){loop();}loop();",
    ] {
        pair(source);
    }
    pair(&format!("print({}true);", "!".repeat(100)));
}
#[test]
fn slot_limit_is_inclusive_and_released_after_calls_and_loop_scopes() {
    let ir = pair(
        "fn f(x:Int)->Int{let y=x+1;return y;}var i=0;while i<5{let value=f(i);i=i+1;print(value);}",
    );
    let first = ir.run_measured_with_io(&mut IoHost::default(), VmLimits::default());
    let peak = first.vm.peak_slots;
    assert!(peak > 0);
    let exact = ir.run_measured_with_io(&mut IoHost::default(), VmLimits { live_slots: peak });
    assert!(exact.result.is_ok());
    assert_eq!(exact.vm.peak_slots, peak);
    let too_small = ir.run_measured_with_io(
        &mut IoHost::default(),
        VmLimits {
            live_slots: peak - 1,
        },
    );
    assert_eq!(too_small.result.unwrap_err().diagnostic.code, "E0320");
    assert!(too_small.vm.peak_slots < peak);
    let again = ir.run_measured_with_io(&mut IoHost::default(), VmLimits { live_slots: peak });
    assert!(again.result.is_ok());
    assert_eq!(again.vm.peak_slots, peak);
}
#[test]
fn eager_frame_capacity_is_admitted_before_allocation_and_remains_host_controlled() {
    let mut source = "fn big(n:Int)->Int{if n>0{return big(n-1);}if false{".to_owned();
    for i in 0..2000 {
        source.push_str(&format!("let unused{i}={i};"));
    }
    source.push_str("}return 7;}print(big(2));");
    let c = compile(&source).unwrap();
    assert_eq!(c.run().unwrap(), ["7"]);
    let ir = c.lower_ir().unwrap();
    let limited = ir.run_measured_with_io(&mut IoHost::default(), VmLimits { live_slots: 3000 });
    assert_eq!(limited.result.unwrap_err().diagnostic.code, "E0320");
    assert_eq!(limited.vm.peak_slots, 2001);
    assert_eq!(ir.run().unwrap(), ["7"]);
}
#[test]
fn cycles_callbacks_generic_factories_and_canonical_propagation_match() {
    let sources=std::collections::BTreeMap::from([
        ("main.origin".into(),"import \"a.origin\" as a;print(a.run());".into()),
        ("a.origin".into(),"import \"b.origin\" as b;import \"std:result\" as r;fn make<T>(x:T)->Fn()->T{return fn [x]()->T{return x;};}fn run()->r.Result<Int,Text>{let value=b.value()?;let get=make(value);return r.ok(get());}".into()),
        ("b.origin".into(),"import \"a.origin\" as a;import \"std:result\" as r;fn value()->r.Result<Int,Text>{return r.ok(9);}".into()),
    ]);
    let p = project::compile_project("main.origin", &sources).unwrap();
    let ast = p.run_measured();
    let ir = p.lower_ir().unwrap();
    let vm = ir.run_measured_with_io(&mut IoHost::default(), VmLimits::default());
    assert_eq!(
        ast.result.map_err(|e| (e.path, *e.diagnostic)),
        vm.result.map_err(|e| (e.path, e.diagnostic))
    );
    assert_eq!(
        metrics(serde_json::to_value(ast.metrics).unwrap()),
        metrics(serde_json::to_value(vm.metrics).unwrap())
    );
}

#[test]
fn frame_quota_failure_aborts_using_owner_and_preserves_preexisting_host_resource() {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };
    struct Workspace {
        path: PathBuf,
        temp: PathBuf,
    }
    impl Drop for Workspace {
        fn drop(&mut self) {
            let path = fs::canonicalize(&self.path).unwrap();
            assert!(
                path.starts_with(&self.temp)
                    && path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("origin-vm-")
            );
            fs::remove_dir_all(path).unwrap();
        }
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
    let root = temp.join(format!(
        "origin-vm-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    let workspace = Workspace { path: root, temp };
    let mut source =
        "import \"std:fs\" as fs;import \"std:result\" as r;fn big(){if false{".to_owned();
    for i in 0..500 {
        source.push_str(&format!("let unused{i}={i};"));
    }
    source.push_str("}}match fs.create_root(){r.Result::Ok{value:root}=>{using writer=fs.open_write_new(root,\"out.txt\"){big();match fs.finish(writer){r.Result::Ok{value:n}=>{print(n);}r.Result::Err{error:e}=>{print(e.error);}}}else failure{print(failure.error);}}r.Result::Err{error:error}=>{print(error);}}");
    let p = project::compile_project(
        "main.origin",
        &std::collections::BTreeMap::from([("main.origin".into(), source)]),
    )
    .unwrap();
    let ir = p.lower_ir().unwrap();
    let mut host = IoHost::new_explicit(None, Some(&workspace.path)).unwrap();
    let cap = host.create_authority().unwrap();
    let existing = host.open_write_new(&cap, "preexisting.txt").unwrap();
    let result = ir.run_measured_with_io(&mut host, VmLimits { live_slots: 128 });
    assert_eq!(result.result.unwrap_err().diagnostic.code, "E0320");
    assert!(result.vm.peak_slots < 128);
    assert_eq!(fs::read(workspace.path.join("out.txt")).unwrap(), b"");
    let report = serde_json::to_value(host.report()).unwrap();
    assert_eq!(report["resources"]["live_handles"], 1);
    assert_eq!(report["resources"]["aborted_writers"], 1);
    host.close_write(
        &existing,
        origin_lang::host_io::CloseReason::ScopeExit,
        false,
    )
    .unwrap();
}
