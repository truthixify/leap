import Init

theorem mobileCase01 (x : Nat) (y : Nat) : (x*y)^2=(x*y)^2 := rfl

theorem mobileCase02 : (1:Int)-2=-1 := by rfl

theorem mobileCase03 (x : Nat) : x/1=x := Nat.div_one x

theorem mobileCase04 (x : Nat) : x%1=0 := Nat.mod_one x

theorem mobileCase05 : ¬False := fun h => h

theorem mobileCase06 (x : Nat) : ∃ y : Nat, y=x := ⟨x, rfl⟩

theorem mobileCase07 (P : Prop) (h1 : P) : P := by
  have h : P := h1
  exact h

theorem mobileCase08 (x : Nat) : x=x := by
  let y := x
  exact Eq.refl y

theorem mobileCase09 (x : Nat) (y : Nat) (z : Nat) (h1 : x=y) (h2 : y=z) : x=z := by
  calc
    x = y := h1
    _ = z := h2

theorem mobileCase10 (x : Nat) : x=x := by
  match x with
  | 0 => rfl
  | n+1 => rfl

theorem mobileCase11 (x : Nat) : x=x := if x=0 then rfl else rfl

theorem mobileCase12 (x : Nat) (y : Nat) : x+y=y+x := by rw [Nat.add_comm]

theorem mobileCase13 (x : Nat) : x+0=x := by simp

theorem mobileCase14 (x : Nat) : x+0=x := by simpa using (rfl : x = x)

theorem mobileCase15 (x : Nat) : x≤x+1 := by omega

theorem mobileCase16 (P : Prop) (h1 : P ∧ P) : P := by
  cases h1 with
  | intro h _ => exact h

theorem mobileCase17 (x : Nat) : 0+x=x := by
  induction x with
  | zero => rfl
  | succ n ih => exact congrArg Nat.succ ih

theorem mobileCase18 (P : Prop) (Q : Prop) (h1 : P) : P ∨ Q := by
  left
  exact h1

theorem mobileCase19 (P : Prop) (Q : Prop) (h1 : Q) : P ∨ Q := by
  right
  exact h1

theorem mobileCase20 (x : Nat) : x=x := by
  have h : (if x=0 then x else x) = x := by
    split
    · rfl
    · rfl
  rfl

theorem mobileCase21 : (2:Nat) < 4 := by decide

theorem mobileCase22 (P : Prop) (h1 : P ∧ P) : P := by
  rcases h1 with ⟨hp, _⟩
  exact hp

theorem mobileCase23 (P : Prop) (h1 : False) : P := by contradiction

theorem mobileCase24 : True := by trivial

theorem mobileCase25 (x : Nat) (y : Nat) : x+y=y+x := by exact Nat.add_comm x y

theorem mobileCase26 (P : Prop) (h1 : P) : P ∧ P := by
  constructor
  · exact h1
  · exact h1

theorem mobileCase27 (x : Nat) : x=x := by rfl

theorem mobileCase28 (P : Prop) (h1 : P) : P := by assumption

theorem mobileCase29 (P : Prop) : P → P := by
  intro hp
  exact hp

theorem mobileCase30 (x : Nat) (y : Nat) : x+y=y+x := by apply Nat.add_comm

theorem mobileCase31 (x : Nat) (y : Nat) : x+y=y+x := by simp [Nat.add_comm]

theorem mobileCase32 (x : Int) : x/1=x := Int.ediv_one x

theorem mobileCase33 (x : Int) : x%1=0 := Int.emod_one x

theorem mobileCase34 (α : Nat) (β : Nat) : α+β=β+α := Nat.add_comm α β

theorem mobileCase35 (x : Nat) : x=x := let a := x; Eq.refl a

theorem mobileCase36 (x : Nat) : x=x := have h : x=x := rfl; h

theorem mobileCase37 (x : Nat) : x=x := match x with
  | 0 => rfl
  | n+1 => rfl

theorem mobileCase38 (x : Nat) : ∃ y : Nat, y=x := Exists.intro x rfl

theorem mobileCase39 (x : Nat) (y : Nat) (h1 : x=y) : y=x := by rw [← h1]

theorem mobileCase40 (x : Nat) : x=x := by dsimp

theorem mobileCase42 (P : Prop) (h1 : P) : P ∧ P := by
  refine And.intro h1 ?_
  exact h1

theorem mobileCase43 (x : Nat) (y : Nat) (h1 : x=y) : x+1=y+1 := by
  subst y
  rfl

theorem mobileCase44 (x : Nat) : x=x := by
  by_cases h : x=0
  · rfl
  · rfl

theorem mobileCase45 (x : Nat) : x+0=x := by
  change x=x
  rfl

theorem mobileCase46 (P : Prop) (h1 : P) : P := by
  suffices P from this
  exact h1

theorem mobileCase47 (P : Prop) (h1 : P) : P ∧ P := And.intro h1 h1

theorem mobileCase48 (x : Nat) : x=x := by
  induction x with
  | zero => rfl
  | succ n ih => exact congrArg Nat.succ ih

theorem mobileCase49 (x : Nat) (y : Nat) (h1 : x=y ∨ x=y) : x=y := by
  rcases h1 with ha | hb
  · exact ha
  · exact hb

theorem mobileCase50 (x : Nat) (y : Nat) (h1 : x<y) : x≤y := by exact Nat.le_of_lt h1

theorem mobileCase51 (x : Nat) (y : Nat) (z : Nat) (h1 : x≤y) (h2 : y≤z) : x≤z := by
  calc
    x ≤ y := h1
    _ ≤ z := h2

theorem mobileCase52 (x : Nat) : 0+x=x := by simp [Nat.zero_add]

theorem mobileCase53 (x : Nat) : 0+x=x := by simp only [Nat.zero_add]

theorem mobileCase54 (x : Nat) (y : Nat) (z : Nat) (h1 : x=y) (h2 : y=z) : x=z := by
  rw [← h1] at h2
  exact h2

theorem mobileCase55 (x : Int) : -(-x)=x := Int.neg_neg x

theorem existsAscii (x : Nat) : exists y : Nat, y=x := ⟨x,rfl⟩

theorem existsGroup (x : Nat) : ∃ (y z : Nat), y = z := ⟨x,x,rfl⟩

theorem existsMulti (x : Nat) : ∃ y z : Nat, y=z := ⟨x,x,rfl⟩

theorem existsImplicit (x : Nat) : ∃ y, x = y := ⟨x, rfl⟩

theorem omegaMixed (a b c : Nat) (h : a≤b) (k : b<c) : a<c := by omega

theorem omegaInt (x y : Int) (h : x<y) : x+1≤y := by omega
