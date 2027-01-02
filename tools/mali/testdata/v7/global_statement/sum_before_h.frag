precision highp float; varying highp vec4 vh;
mat2 z; float k;
void f() { k = abs(vh.x) * 0.125 + 0.25; z = mat2(0.1, 0.2, 0.3, 0.4); }
void main() { f(); gl_FragColor = vec4(z[0], k, 1.0); }
