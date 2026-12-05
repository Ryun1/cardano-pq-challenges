-- [KIT-TOY] The toy's BASE program applied to its case e, (B #00) and (I 1),
-- as the judge applies it; run-ci.sh section 2 runs it directly. A
-- challenge replaces it with its own.
(program 1.1.0 [[(lam a (lam b [[(builtin addInteger) [(builtin unIData) a]] [[(builtin addInteger) [(builtin unIData) b]] (con integer 0)]])) (con data (B #00))] (con data (I 1))])
