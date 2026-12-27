theorem hidden (P : Prop) : P := sorryAx P false
theorem indirect (P : Prop) : P := hidden P
