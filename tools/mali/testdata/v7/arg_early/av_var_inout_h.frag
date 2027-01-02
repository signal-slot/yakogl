precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
vec4 G[2];
float k2;
int n;
void main() {
    float r = 0.0;
    vec4 l[2]; l[0] = vec4(d.x); l[1] = vec4(d.y); vec2 t = vec2(l[0].x, l[1].y); r = t.x * d.z + t.y;
    gl_FragColor = vec4(r);
}
