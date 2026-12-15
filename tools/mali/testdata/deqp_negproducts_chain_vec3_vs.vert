attribute vec4 dEQP_Position; attribute vec3 a_a; uniform vec3 u; varying mediump vec3 v;
void main(){ gl_Position = dEQP_Position; v = a_a * u * -1.5; }
