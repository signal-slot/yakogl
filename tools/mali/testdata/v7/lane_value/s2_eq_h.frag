precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { vec2 p; float q; };
void main() {
    float r = 0.0;
    S s; s.p = d.xy; s.q = k;
    float t = (s.p.y = k); r = t;
    gl_FragColor = vec4(r, vec3(s.p.x, s.p.y, s.p.x));
}
