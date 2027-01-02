precision mediump float; varying highp vec4 vh;
mat4 z;
void g() { z = mat4(0.5); }
void f() { g(); }
void main() { f(); gl_FragColor = vec4((z * vh).xyz * 0.5 + 0.25, 1.0); }
