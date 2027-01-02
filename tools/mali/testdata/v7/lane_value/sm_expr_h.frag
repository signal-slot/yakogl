precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { mat3 p; float q; };
void main() {
    float r = 0.0;
    S s; s.p = mat3(d.xyz, d.yzw, d.zwx); s.q = k;
    r = (s.p[1].x = k) * d.w + d.z;
    gl_FragColor = vec4(r, vec3(s.p[1].x, s.p[1].y, s.p[1].z));
}
