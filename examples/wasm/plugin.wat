(module
 (memory (export "memory") 1 1)
 (func (export "transform") (param $len i32) (result i32)
   local.get $len i32.const 33 i32.store8
   local.get $len i32.const 1 i32.add))
