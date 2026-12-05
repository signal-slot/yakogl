attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;

void main()
{
    gl_Position = a_position;
    mediump vec3 coords = vec3(a_coords);
    mediump vec3 arr[4];
    arr[ui_zero]  = vec3(coords);
    arr[ui_one]   = vec3(coords) * 0.5;
    arr[ui_two]   = vec3(coords) * 0.25;
    arr[ui_three] = vec3(coords) * 0.125;
    mediump vec3 res = vec3(0.0);
    res += arr[ui_zero];
    res += arr[ui_one];
    res += arr[ui_two];
    res += arr[ui_three];
    v_color = vec4(res, 1.0);
}
