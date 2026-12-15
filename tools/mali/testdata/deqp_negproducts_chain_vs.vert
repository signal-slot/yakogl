attribute vec4 dEQP_Position; attribute float a_e; attribute float a_j; varying mediump float e;
void main(){ gl_Position = dEQP_Position * (a_e * a_j * -2.0); e = a_e; }
