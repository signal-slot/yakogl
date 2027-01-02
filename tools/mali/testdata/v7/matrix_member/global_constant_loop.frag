precision highp float; varying highp vec4 vh; uniform mat2 m2; uniform mat3 m; uniform bool q;
struct U { mat2 b; }; U u;
void main() { vec2 r = vec2(0.0); for (int i = 0; i < 3; i++) { u.b = mat2(1.0, 2.0, 3.0, 4.0); u.b[0] *= vh.xy; r += u.b * vh.zw; } gl_FragColor = vec4(r, 0.0, 1.0); }
