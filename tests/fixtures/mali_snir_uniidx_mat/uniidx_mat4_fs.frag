precision mediump float;
varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one, ui_two;
uniform highp mat4 u_arr[3];

void main()
{
    highp vec4 c = v_coords;
    highp vec4 r = u_arr[ui_two] * c;
    gl_FragColor = vec4(r.x, r.y, r.x + r.y, 1.0);
}
