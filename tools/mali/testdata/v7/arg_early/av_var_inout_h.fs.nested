precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
vec4 G[2];
float k2;
int n;
float wi(inout vec4 x[2]) { x[0].x = k; return d.z; }
float use(vec4 p[2], float y) { return p[0].x * y + p[1].y; }
void main() {
    float r = 0.0;
    vec4 l[2]; l[0] = vec4(d.x); l[1] = vec4(d.y); r = use(l, wi(l));
    gl_FragColor = vec4(r);
}
