attribute vec4 dEQP_Position; attribute float a_e; attribute float a_j; varying mediump float e;
void main(){ gl_Position = dEQP_Position * (log(a_e) * -2.0); e = a_e; }
