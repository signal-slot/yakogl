precision mediump float;
precision mediump int;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { vec3 p; float q; };
void main() {
    float r = 0.0;
    S s[2]; s[0].p = d.xyz; s[0].q = k; s[1].p = d.yzw; s[1].q = d.x;
    if ((s[1].p.y = k) > 1.0) r = d.w; else r = d.z;
    gl_FragColor = vec4(r, vec3(s[1].p.x, s[1].p.y, s[1].p.z));
}
