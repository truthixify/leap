theorem boundary (x y : Int) (a : x + 4 ≤ y) (b : y ≤ 9) : x ≤ 6 :=
  @Int.le_add_one x 5 (Int.le_of_add_le_add_right (Int.le_trans a b))
