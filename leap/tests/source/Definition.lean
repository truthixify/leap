def keep (P : Prop) (p : P) : P := p
theorem keepAgain (P : Prop) (p : P) : P := keep P p
