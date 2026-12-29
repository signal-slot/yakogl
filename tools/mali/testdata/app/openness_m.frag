precision mediump float;
varying vec4 v;
varying vec3 w;
uniform sampler2D u_height;
uniform vec3 u_offsets[6];
uniform float u_reach;
/* how open the ground around a point is: heights sampled in the surface's own frame */
void main() {
    vec3 up = normalize(w);
    vec3 east = normalize(vec3(up.y, -up.x, 0.0) + vec3(0.001, 0.0, 0.0));
    mat3 local = mat3(east, cross(up, east), up);
    float open = 0.0;
    for (int i = 0; i < 6; i++) {
        vec3 at = v.xyz + local * u_offsets[i] * u_reach;
        open += clamp((at.z - texture2D(u_height, at.xy).r) * 4.0, 0.0, 1.0);
    }
    gl_FragColor = vec4(vec3(open / 6.0), 1.0);
}
