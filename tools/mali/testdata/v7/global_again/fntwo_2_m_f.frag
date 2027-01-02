precision mediump float; varying highp vec4 vh; uniform mat2 um;
mat2 z = mat2(0.25, 0.625, 1.0, 1.375);
void f() { z = mat2(0.75, 1.125, 1.5, 1.875); } void g() { z = mat2(1.25, 1.625, 2.0, 0.375); }
void main() { f(); if (vh.y > 0.0) g(); gl_FragColor = vec4(z[0] + z[1], 0.5, 1.0) + vec4(0.0); }
