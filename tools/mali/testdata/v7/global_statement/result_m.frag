precision mediump float; varying highp vec4 vh;
mat2 z; float w;
float f2(float x) { z = mat2(1.00, 1.25, 1.50, 1.75); return x; }
void main() { w = f2(3.5); gl_FragColor = vec4(vec3(z[1], w), 1.0); }
