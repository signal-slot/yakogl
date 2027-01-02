#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
void main() {
    float r = 0.0;
    ivec2 a[2]; a[0] = ivec2(d.xy); a[1] = ivec2(d.zw);
    int t = (a[1].y = int(k)); r = float(t);
    o = vec4(r, vec3(float(a[1].x), float(a[1].y), float(a[1].x)));
}
