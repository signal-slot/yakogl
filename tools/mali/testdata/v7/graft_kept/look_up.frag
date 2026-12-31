precision highp float;
varying highp vec4 v;
uniform vec4 u[3];
uniform int n;
uniform bool q;
uniform highp sampler2D s;
void main() {
    int i = n + 1;
    vec3 r = texture2D(s, u[i].xy).xyz * (q ? 1.0 : 0.5);
    gl_FragColor = vec4(r, 1.0);
}
