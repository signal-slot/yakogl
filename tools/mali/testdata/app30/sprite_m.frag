precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_sheet;
uniform vec4 u_tint;
uniform float u_flash;
void main() {
    vec4 c = texture2D(u_sheet, v_uv) * u_tint;
    if (c.a < 0.01)
        discard;
    c.rgb = mix(c.rgb, vec3(1.0), u_flash);
    gl_FragColor = c;
}
