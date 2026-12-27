import Init.Data.Nat.Basic

theorem addZero (n : Nat) : n + 0 = n := by
  exact Nat.add_zero n
