-- The toy baseline: λa b. a + (b + 0), each argument a Data integer.
-- Kept for review only: the judge never reads src/. It scores
-- program.flat.hex, which is this text encoded:
--   judge/bin/uplc-judge import baseline/src/toy.uplc --out <file>
(program 1.1.0
  (lam a (lam b
    [ [ (builtin addInteger) [ (builtin unIData) a ] ]
      [ [ (builtin addInteger) [ (builtin unIData) b ] ] (con integer 0) ] ])))
