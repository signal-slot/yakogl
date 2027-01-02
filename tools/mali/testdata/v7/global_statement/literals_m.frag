precision mediump float; varying highp vec4 vh;
mat2 z; vec3 k;
void f() { k = vh.xyz * 0.25 + 0.125; z = mat2(0.1, 0.2, 0.3, 0.4); k = k * 0.5; }
void main() { f(); gl_FragColor = vec4((z[0] + z[1]) * 0.5 + k.xy * 0.25, k.z, 1.0); }
