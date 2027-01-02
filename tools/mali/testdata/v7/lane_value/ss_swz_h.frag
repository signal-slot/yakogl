precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct T { vec3 p; };
struct S { T t; float q; };
void main() {
    float r = 0.0;
    S s; s.t.p = d.xyz; s.q = k;
    vec2 t = (s.t.p.zx = d.zw); r = t.x * d.w + t.y;
    gl_FragColor = vec4(r, vec3(s.t.p.x, s.t.p.y, s.t.p.z));
}
