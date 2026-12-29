# check.sh DIR: prints what the six logs give
cd $1; for i in straight block rest fire long; do echo "== $i"; CARGO_TARGET_DIR=$1/target cargo run -q --bin keep -- inputs/$i.json 2>&1; done
