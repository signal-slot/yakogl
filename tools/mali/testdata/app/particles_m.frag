precision mediump float;
varying float v_age;
uniform sampler2D u_sprite;
uniform vec4 u_from;
uniform vec4 u_to;
void main() {
    vec4 c = texture2D(u_sprite, gl_PointCoord) * mix(u_from, u_to, v_age);
    if (c.a < 0.01) discard;
    gl_FragColor = vec4(c.rgb * c.a, c.a);
}
