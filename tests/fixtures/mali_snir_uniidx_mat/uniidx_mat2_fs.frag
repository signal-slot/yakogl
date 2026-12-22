precision mediump float;
varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one, ui_two;
uniform highp mat2 u_arr[3];

void main()
{
    highp vec2 r = u_arr[ui_two] * v_coords.xy;
    gl_FragColor = vec4(r.x, r.y, r.x + r.y, 1.0);
}
