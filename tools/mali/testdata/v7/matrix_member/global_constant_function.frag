precision highp float; varying highp vec4 vh; uniform mat2 m2; uniform mat3 m; uniform bool q;
struct U { mat2 b; }; U u;
void f() { u.b = mat2(1.0, 2.0, 3.0, 4.0); }
void main() { u.b = m2; f(); u.b[0].x = vh.w; gl_FragColor = vec4(u.b * vh.xy, 0.0, 1.0); }
