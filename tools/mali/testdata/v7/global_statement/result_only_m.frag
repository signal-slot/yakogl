precision mediump float; varying highp vec4 vh;
mat2 z;
float f2() { z = mat2(1.00, 1.25, 1.50, 1.75); return 2.0; }
void main() { float w = f2(); gl_FragColor = vec4(vec3(z[1], w), 1.0); }
