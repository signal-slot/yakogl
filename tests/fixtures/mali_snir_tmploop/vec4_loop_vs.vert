attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform mediump int ui_four;

void main()
{
    gl_Position = a_position;
    mediump vec4 arr[40];
    arr[0] = vec4(0.125, 0.25, 0.5, 1.0);
    arr[1] = vec4(0.125, 0.25, 0.5, 1.0) * 0.5;
    arr[2] = vec4(0.125, 0.25, 0.5, 1.0) * 0.25;
    arr[3] = vec4(0.125, 0.25, 0.5, 1.0) * 0.125;
    int i = 4;
    arr[i++] = vec4(4.0);
    arr[i++] = vec4(5.0);
    arr[i++] = vec4(6.0);
    arr[i++] = vec4(7.0);
    arr[i++] = vec4(8.0);
    arr[i++] = vec4(9.0);
    arr[i++] = vec4(10.0);
    arr[i++] = vec4(11.0);
    arr[i++] = vec4(12.0);
    arr[i++] = vec4(13.0);
    arr[i++] = vec4(14.0);
    arr[i++] = vec4(15.0);
    arr[i++] = vec4(16.0);
    arr[i++] = vec4(17.0);
    arr[i++] = vec4(18.0);
    arr[i++] = vec4(19.0);
    arr[i++] = vec4(20.0);
    arr[i++] = vec4(21.0);
    arr[i++] = vec4(22.0);
    arr[i++] = vec4(23.0);
    arr[i++] = vec4(24.0);
    arr[i++] = vec4(25.0);
    arr[i++] = vec4(26.0);
    arr[i++] = vec4(27.0);
    arr[i++] = vec4(28.0);
    arr[i++] = vec4(29.0);
    arr[i++] = vec4(30.0);
    arr[i++] = vec4(31.0);
    arr[i++] = vec4(32.0);
    arr[i++] = vec4(33.0);
    arr[i++] = vec4(34.0);
    arr[i++] = vec4(35.0);
    arr[i++] = vec4(36.0);
    arr[i++] = vec4(37.0);
    arr[i++] = vec4(38.0);
    arr[i++] = vec4(39.0);
    mediump vec4 res = vec4(0.0);
    for (int i = 0; i < ui_four; i++)
        res += arr[i];
    v_color = vec4(res);
}
