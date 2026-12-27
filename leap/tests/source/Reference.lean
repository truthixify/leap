theorem carry (P : Prop) (p : P) : P := p
theorem usePrevious (P : Prop) (p : P) : P := carry P p
