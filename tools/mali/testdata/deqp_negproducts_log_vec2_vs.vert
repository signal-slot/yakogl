attribute vec4 dEQP_Position; attribute vec2 a_a; varying mediump vec2 v;
void main(){ gl_Position = dEQP_Position; v = -0.5 * log(a_a); }
