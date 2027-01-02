precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { vec3 p; float q; };
S s;
void main() {
    float r = 0.0;
    s.p = d.xyz; s.q = k;
    vec2 t = (s.p.zx += d.zw); r = t.x * d.w + t.y;
    gl_FragColor = vec4(r, vec3(s.p.x, s.p.y, s.p.z));
}
