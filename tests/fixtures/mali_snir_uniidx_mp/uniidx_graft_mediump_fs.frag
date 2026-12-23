precision mediump float;
varying highp vec4 v_coords;
uniform mediump int ui_zero, ui_one, ui_two;
uniform mediump mat2 u_arr[3];

void main()
{
    highp vec2 c = v_coords.xy;
    highp vec2 r = u_arr[ui_two] * c;
    gl_FragColor = vec4(r.x, r.y, r.x + r.y, 1.0);
}
