precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
uniform vec4 u_color;
uniform float u_opacity;
float threshold(vec2 cell) {
    float a = mod(cell.x, 2.0);
    float b = mod(cell.y, 2.0);
    float c = mod(floor(cell.x * 0.5), 2.0);
    float d = mod(floor(cell.y * 0.5), 2.0);
    float fine = a == b ? (a == 0.0 ? 0.0 : 1.0) : (a == 0.0 ? 3.0 : 2.0);
    float coarse = c == d ? (c == 0.0 ? 0.0 : 1.0) : (c == 0.0 ? 3.0 : 2.0);
    return (fine * 4.0 + coarse + 0.5) / 16.0;
}
void main() {
    if (u_opacity < threshold(floor(gl_FragCoord.xy)))
        discard;
    float light = 0.3 + 0.7 * max(normalize(v_normal).z, 0.0);
    gl_FragColor = vec4(u_color.rgb * light, 1.0);
}
