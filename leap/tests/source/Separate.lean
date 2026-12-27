theorem itemOne (P : Prop) (h : P) : P := h
theorem itemTwo (P : Prop) (h : P) : P := itemOne P h
theorem itemThree (P : Prop) (h : P) : P := itemTwo P h
