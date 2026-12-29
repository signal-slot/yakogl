precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_image;
uniform vec2 u_size;
uniform float u_curve;
void main() {
    vec2 c = v_uv * 2.0 - 1.0;
    vec2 bent = c * (1.0 + u_curve * dot(c, c));
    vec2 at = bent * 0.5 + 0.5;
    if (any(lessThan(at, vec2(0.0))) || any(greaterThan(at, vec2(1.0)))) {
        gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    vec3 rgb = texture2D(u_image, at).rgb;
    float scan = 0.85 + 0.15 * cos(at.y * u_size.y * 6.2831853);
    gl_FragColor = vec4(rgb * scan, 1.0);
}
