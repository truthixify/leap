theorem takeLeft (α β : Prop) (p : α ∧ β) : α := by
  exact p.left
