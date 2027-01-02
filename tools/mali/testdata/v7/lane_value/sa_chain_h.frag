precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { vec3 p[2]; };
void main() {
    float r = 0.0;
    S s; s.p[0] = d.xyz; s.p[1] = d.yzw;
    float t = s.p[1].x = s.p[1].y = k; r = t;
    gl_FragColor = vec4(r, vec3(s.p[1].x, s.p[1].y, s.p[1].z));
}
