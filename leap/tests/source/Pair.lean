theorem pairAgain (P : Prop) (p : P) : P ∧ P := by
  constructor
  · exact p
  · exact p
