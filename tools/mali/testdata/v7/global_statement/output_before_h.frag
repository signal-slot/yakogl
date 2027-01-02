precision highp float; varying highp vec4 vh;
mat2 z;
void f() { gl_FragColor.w = 0.25; z = mat2(0.1, 0.2, 0.3, 0.4); }
void main() { gl_FragColor = vh; f(); gl_FragColor.xy = z[0]; }
