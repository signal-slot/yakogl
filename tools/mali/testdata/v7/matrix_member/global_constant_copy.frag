precision highp float; varying highp vec4 vh; uniform mat2 m2; uniform mat3 m; uniform bool q;
struct U { mat2 b; }; U u;
void main() { u.b = mat2(1.0, 2.0, 3.0, 4.0); mat2 k = u.b; gl_FragColor = vec4(k[0] * vh.x + k[1], 0.0, 1.0); }
