"""Keep Transformers model imports discoverable by its runtime filesystem scan.

`transformers.models.__init__` computes its lazy import tree using
`os.listdir(__file__'s parent)` and reads neighboring `.py` sources. PYZ
imports synthesize a nonexistent `__init__.pyc` path in onedir bundles, so
this package and descendant modules must be collected as physical `.py` files.
"""
module_collection_mode = "py"
