precision mediump float; varying highp vec4 vh;
mat2 z; float w;
void f2(inout float x) { z = mat2(1.00, 1.25, 1.50, 1.75); x = x * 2.0; }
void main() { w = vh.x; f2(w); gl_FragColor = vec4(vec3(z[1], w), 1.0); }
